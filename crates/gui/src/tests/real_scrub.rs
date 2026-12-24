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
//! - **The checkerboard in play.** The same rig on the CPU march (marches kept) in the state map's stain, settled at 2,
//!   played on to 3 a landing at a time (the playhead moved a hair every frame, so it advances on each), then left to
//!   settle, under each setting, the camera still unless said:
//!   - `checkerboard_in_play_lags_one_landing_at_most_and_none_at_rest`: no frame in play presents a texel more than one
//!     landing behind; at rest none is, and every quad drawn holds the CPU march's records at 3 byte for byte.
//!     Control: the side that never asks for the fill-in.
//!   - `checkerboard_a_playhead_far_ahead_is_caught_up_whole`: the side at rest at 2, the playhead jumped to 6: no
//!     picture presented stands at a landing between. Control: the side that steps to any playhead in halves.
//!   - `checkerboard_in_play_a_texel_marches_one_landing_a_turn`: under Permanent, checkered jobs are asked and no
//!     texel goes on more than one landing in one job from a kept march: a landing takes two frames, half its texels
//!     each. Control: the playhead's landing asked checkered on every frame it advances, a texel marching two landings
//!     on its turn.
//!   - `checkerboard_in_play_the_three_states`: Permanent asks for checkered jobs and presents a picture a landing
//!     behind; Motion only and Off ask for none and never present one. Control: every setting read as Permanent.
//!   - `checkerboard_at_rest_the_figure_is_the_full_frames`: the figure at rest under Permanent, read back as the export
//!     reads it, is Off's pixel for pixel. Control: the side that never asks for the fill-in.
//!   - `checkerboard_in_a_pan_motion_only_checkers`: the same play with the camera panning a thousandth of the plane a
//!     frame: Motion only asks for checkered jobs, Off for none. Control: the camera read as still.
//!   - `checkerboard_in_play_a_kept_colour_is_the_texels_own`: the figure is drawn every frame; on the frame the play
//!     presents its last landing, half of it a landing behind, the figure with its colours kept equals, pixel for
//!     pixel, the one with every texel behind shaded again from its records. Control: every colour kept, a fresh
//!     texel's too.
//!   - `checkerboard_in_play_contours_are_the_last_whole_pictures`: on every frame the contours read the last whole
//!     picture presented, some frames showing one a landing behind. Control: the checkered picture's own records read.
//!   - `checkerboard_in_play_every_texel_has_its_interval_steps`: no sample of a picture in play is without its interval
//!     steps, under Permanent or Off. Control: a source that keeps no march.
//!   - `checkerboard_on_the_page_plays_in_halves_and_rests_whole`: the same play on the browser's march, a share a frame
//!     on the calling thread: checkered jobs are asked, no texel goes on two landings in one job, no march begins again
//!     from 0, no picture in play lags more than a landing, every sample has its interval steps, and at rest the figure is
//!     the worker threads' Off and its quads the march's records. Control: a play that checkers nothing.
//!   - `checkerboard_an_export_in_play_is_whole`: the app playing under Permanent; an export asked for on a frame that
//!     presents a picture a landing behind is taken with no texel behind, at the playhead. Control: the export that
//!     neither turns the checkerboard off nor waits.
//! - `an_export_waiting_on_a_failed_figure_holds_no_playback`: the app playing with its figure failed (a horizon past
//!   the cap) and an export asked for moves its playhead. Control: the figure counted as shown before its failure is
//!   checked, which holds the playhead for the export.
//!   - `checkerboard_a_new_picture_of_the_same_classes_is_shaded_behind_under_its_own_inputs`: two pictures, one after
//!     the other, every texel a landing behind under each and no colour kept, the second's inputs another landing's:
//!     the canvas's hold, after the second is drawn, shades under the second's inputs. Control: the hold set again
//!     only where its classes differ.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Checkerboard, Horizon, Quality, SimConfig};
use engine::field::{Cancel, Cpu, CpuKept, Field, FieldBackend, FieldError, Kept, Stored};
use engine::field_service::Body;
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::QuadSource;

use super::support::{frame_texts, headless, rejects, rejects_with};
use crate::app::App;
use crate::capture::FORMAT;
use crate::explore::manifold_view::point;
use crate::explore::time::playhead_edit;
use crate::layout::Placement;
use crate::real::paced::Paced;
use crate::real::{start, RealCanvas};
use crate::side::{CheckerControls, EngineSide, FigureView, PlannerControls, RealSide};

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

// ---- The checkerboard in play. -------------------------------------------------------------------------------------

/// What a play under a checkerboard setting came to.
struct Play {
    /// The presented picture's lag on each frame the playhead moved on.
    moving: Vec<u32>,
    /// Its lag once the playhead stood and the side settled.
    resting: Option<u32>,
    /// The checkered jobs the side asked for.
    checkered: u64,
    /// The landing and flavour of the jobs asked in play, a run of one once: `true` checkered.
    flavours: Vec<(Option<u32>, bool)>,
    /// The marches begun from zero after the landing of the play's first march from zero (in a pan, the cover's).
    from_zero_after_first: u64,
    /// The most landings one texel went on in one job of the play, from a kept march.
    max_step: u32,
    landing: Option<Option<u32>>,
    quads: usize,
    drawn: Vec<(SimConfig, Body)>,
    /// The figure as the export reads it, on the frame the play presented its last landing, and at rest.
    in_play: Vec<u8>,
    /// The same picture presented again with no colour kept, every texel behind shaded from its record.
    in_play_reshaded: Vec<u8>,
    /// The texels the side classed kept over the play.
    kept: u64,
    pixels: Vec<u8>,
    /// Each frame's lag and the picture its contours read, by the canvas's count.
    lines: Vec<(Option<u32>, Option<u64>)>,
    /// The samples with no interval steps, summed over the pictures of the play.
    uncounted: usize,
}

/// The planner's controls of the rig: one worker's view, nothing refined; the camera's clock at `time` seconds.
fn planner_at(time: f64, motion: bool) -> PlannerControls {
    PlannerControls {
        foveation: false,
        focus_weight: 1.0,
        stand_in: false,
        gpu: false,
        time,
        motion,
        refine: false,
        max_rel_depth: crate::windows::quality::tier_settings(crate::windows::quality::AUTO_TIER)
            .max_rel_depth,
        frame_budget_ms: None,
    }
}

/// The view settled at 2, played on a landing at a time to 3, then left to settle at 3: the side on the CPU march
/// (marches kept), `setting` the checkerboard, `controls` its controls. The figure is drawn on every frame, as the
/// window draws it. Where `pan`, the camera pans the view's span on every frame of the play, swaying within a hundredth
/// of the plane at 60 frames a second, the side's motion on.
fn play(setting: Checkerboard, controls: CheckerControls, pan: bool) -> Play {
    play_on(
        Threaded::with_workers(Arc::new(Cpu), 1),
        setting,
        controls,
        pan,
    )
}

/// [`play`] following `source`.
fn play_on(
    source: impl engine::quadtree::planner::QuadSource + 'static,
    setting: Checkerboard,
    controls: CheckerControls,
    pan: bool,
) -> Play {
    let (sim, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    canvas
        .contours_the_checker
        .store(controls.contours_the_checker, Ordering::SeqCst);
    let mut side = RealSide::with_canvas(sim, render, canvas.clone()).following(source);
    side.checker_controls = controls;
    side.set_quad_resolution(N);
    side.set_planner(planner_at(0.0, false));
    let view = FigureView {
        size: [48, 48],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 48, 48],
        background: [0, 0, 0],
    };
    side.figure_view(view);
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(8.0))),
        no_history: false,
    });
    // A stain of the state itself, which moves every landing: a texel a landing behind shows.
    let stain = engine::contract::stain::preset::graph(
        engine::contract::stain::preset::Section::Production,
        "state_map",
    )
    .expect("the state map");
    side.engine().set_field(SetField {
        edit: Edit::Render(engine::contract::set_field::RenderField::StainGraph(stain)),
        no_history: false,
    });
    let quality = side.engine().snapshot().sim.quality.clone();
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Quality(Quality {
            checkerboard: setting,
            ..quality
        })),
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
    side.wait_for_stain();
    let draw = |side: &RealSide| {
        let figure = side.figure(view.placement).expect("the canvas");
        crate::share::read_figure(
            figure.as_ref(),
            FORMAT,
            crate::share::Frame {
                window: [48, 48],
                clip: [0, 0, 48, 48],
            },
            1,
            [0, 0, 0, 255],
            &Default::default(),
        )
        .expect("the figure read back")
        .bytes
    };
    draw(&side);
    // Each frame moves the playhead on, a landing at a time, a hair within the landing until the side has caught up:
    // the play goes at the march's pace, whatever the machine's load.
    let mut moving = Vec::new();
    let mut in_play = Vec::new();
    let mut in_play_reshaded = Vec::new();
    let lines_of = |side: &RealSide| (side.lag(), side.figure_scalars().map(|s| s.id));
    let mut lines = vec![lines_of(&side)];
    let mut uncounted = 0;
    let mut max_step = 0;
    let mut frames = 0u32;
    // A hang guard, not a measurement: a control that marches every landing from zero takes minutes on a loaded runner.
    let play_end = Instant::now() + Duration::from_secs(900);
    let mut span = [0.0, 0.0, 1.0, 1.0];
    let flavours_before = side.asked_flavours.len();
    let mut from_zero_after_first = 0;
    // The landing the play's first march from zero fell in.
    let mut began: Option<u32> = None;
    for k in landing(2) + 1..=landing(3) {
        let mut t = f64::from(k) / 8.0;
        // In a pan the view's own quads wait for the camera to stop: the landing is given a few frames instead.
        let mut at_k = 0;
        loop {
            at_k += 1;
            assert!(Instant::now() < play_end, "the play never caught up at {k}");
            side.engine().set_field(playhead_edit(t));
            // The pan moves the view's span over the plane, the anchor kept, as a drag does. It sways within a hundredth
            // of the plane: a drift a frame would reveal new quads (marched from zero) on a loaded machine's extra frames.
            if pan {
                frames += 1;
                side.set_planner(planner_at(f64::from(frames) / 60.0, true));
                let shift = 0.01 * (f64::from(frames) / 20.0).sin();
                span = [shift, 0.0, 1.0 + shift, 1.0];
                side.show_span(span);
            } else {
                frame(&mut side);
            }
            let drawn = draw(&side);
            // The play's last landing presented checkered: the picture whose kept colours the kept-colour test reads,
            // the same landing in every run.
            // Once: the picture shown again is no longer the one whose colours were kept.
            if in_play.is_empty()
                && side.lag() == Some(1)
                && side.drawn_landing() == Some(Some(landing(3)))
            {
                in_play = drawn;
                side.reshade_every_texel_behind();
                in_play_reshaded = draw(&side);
            }
            moving.extend(side.lag());
            lines.push(lines_of(&side));
            uncounted += uncounted_texels(&canvas);
            max_step = max_step.max(side.marched().map_or(0, |m| m.max_step));
            // `marched` is the last frame's: summed over the landings after the one the first march from zero fell in.
            // In a pan that is the cover's first march, which must begin from zero: the view's own quads in flight may
            // deliver a landing before the cover is asked for at all.
            let from_zero = side.marched().map_or(0, |m| m.from_zero);
            match began {
                Some(b) if k > b => from_zero_after_first += from_zero,
                None if k > landing(2) && from_zero > 0 => began = Some(k),
                _ => {}
            }
            // In a pan, six frames at least and the landing drawn: a cover quad is checkered only where its landing
            // before is held, so a playhead that outruns a slow machine's march would never checker one.
            let drawn = side.drawn_landing() == Some(Some(k));
            if settled(&side) || (pan && at_k >= 6 && drawn) {
                break;
            }
            t += 1e-9;
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let flavours = side.asked_flavours[flavours_before..].to_vec();
    // At rest, the camera's clock running on: a pan ends once it has stood still a while.
    let rest_end = Instant::now() + Duration::from_secs(300);
    let mut rested = 0;
    while rested < 8 || !settled(&side) {
        assert!(Instant::now() < rest_end, "the side never settled at 3");
        if pan {
            frames += 1;
            side.set_planner(planner_at(f64::from(frames) / 60.0, true));
        }
        side.show_span(span);
        draw(&side);
        rested += 1;
        std::thread::sleep(Duration::from_millis(15));
    }
    let pixels = draw(&side);
    Play {
        moving,
        resting: side.lag(),
        checkered: side.checkered_asks,
        flavours,
        from_zero_after_first,
        max_step,
        landing: side.drawn_landing(),
        quads: side.refinement().map_or(0, |r| r.quads),
        drawn: side.drawn_bodies(),
        in_play,
        in_play_reshaded,
        kept: side.kept_texels,
        pixels,
        lines,
        uncounted,
    }
}

/// The samples of the picture on `canvas` whose interval steps are not known.
fn uncounted_texels(canvas: &RealCanvas) -> usize {
    let picture = canvas.current().1;
    let samples = picture.field.outcomes.len();
    picture.steps.as_ref().map_or(samples, |steps| {
        steps
            .chunks_exact(4)
            .filter(|n| **n == engine::field::NO_STEPS.to_le_bytes())
            .count()
    })
}

/// Each quad drawn holds the CPU march's records at landing 24, whole.
fn check_whole_at_3(run: &Play) {
    assert_eq!(
        run.landing,
        Some(Some(landing(3))),
        "the figure is not at 3"
    );
    assert_eq!(
        run.drawn.len(),
        run.quads,
        "a quad of the view is not drawn"
    );
    for (sim, body) in &run.drawn {
        let own = Cpu
            .stored_at(sim, [N; 2], 0, Some(landing(3)), &Cancel::new())
            .expect("the quad's march")
            .expect("a march nothing cancelled");
        assert!(
            payload_bytes(body) == payload_bytes(&Body::Stored(own)),
            "a quad drawn at rest is not the march's records at landing {}",
            landing(3)
        );
    }
}

fn check_lag(run: &Play) {
    assert!(
        run.moving.iter().all(|&l| l <= 1),
        "a frame in play lagged more than one landing: {:?}",
        run.moving
    );
    assert_eq!(run.resting, Some(0), "the picture at rest lags");
}

/// Permanent checkers the play; Motion only, the camera still, and Off never do.
fn check_states(permanent: &Play, motion_only: &Play, off: &Play) {
    assert!(
        permanent.checkered > 0 && permanent.moving.contains(&1),
        "Permanent did not checker the play: {} checkered jobs, lags {:?}",
        permanent.checkered,
        permanent.moving
    );
    for (name, run) in [("Motion only", motion_only), ("Off", off)] {
        assert!(
            run.checkered == 0 && run.moving.iter().all(|&l| l == 0),
            "{name} checkered a play with the camera still: {} checkered jobs, lags {:?}",
            run.checkered,
            run.moving
        );
    }
}

fn check_rest_equals_full(on: &Play, off: &Play) {
    assert_eq!(
        on.pixels.len(),
        off.pixels.len(),
        "the figures differ in size"
    );
    let differ = on
        .pixels
        .chunks(4)
        .zip(off.pixels.chunks(4))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        differ, 0,
        "{differ} pixels of the figure at rest differ from the full frame's"
    );
}

struct Plays {
    permanent: Play,
    motion_only: Play,
    off: Play,
}

fn plays() -> &'static Plays {
    static RUNS: OnceLock<Plays> = OnceLock::new();
    RUNS.get_or_init(|| Plays {
        permanent: play(Checkerboard::Permanent, CheckerControls::default(), false),
        motion_only: play(Checkerboard::MotionOnly, CheckerControls::default(), false),
        off: play(Checkerboard::Off, CheckerControls::default(), false),
    })
}

/// The lag is at most one landing in play and none at rest, where the records drawn are the landing's whole.
/// Control: the side that never asks for the fill-in.
#[test]
fn checkerboard_in_play_lags_one_landing_at_most_and_none_at_rest() {
    let runs = plays();
    for run in [&runs.permanent, &runs.motion_only, &runs.off] {
        check_lag(run);
        check_whole_at_3(run);
    }
    let unfilled = play(
        Checkerboard::Permanent,
        CheckerControls {
            no_fill_in: true,
            ..Default::default()
        },
        false,
    );
    rejects_with("no fill-in", "the picture at rest lags", || {
        check_lag(&unfilled)
    });
    rejects_with("no fill-in", "a quad drawn at rest", || {
        check_whole_at_3(&unfilled)
    });
}

fn check_lines(run: &Play) {
    let checkered = run.lines.iter().filter(|l| l.0 == Some(1)).count();
    assert!(checkered > 0, "the play presented no picture behind");
    let mut whole = None;
    for (frame, &(lag, read)) in run.lines.iter().enumerate() {
        assert!(read.is_some(), "frame {frame} has no contours to draw");
        if lag == Some(0) {
            whole = read;
        }
        assert_eq!(
            read, whole,
            "the contours of frame {frame} are not of the last whole picture"
        );
    }
}

/// The contours of a picture with texels a landing behind are the last whole picture's. Control: the checkered
/// picture's own records read.
#[test]
fn checkerboard_in_play_contours_are_the_last_whole_pictures() {
    check_lines(&plays().permanent);
    let across = play(
        Checkerboard::Permanent,
        CheckerControls {
            contours_the_checker: true,
            ..Default::default()
        },
        false,
    );
    rejects_with(
        "contours across the checker",
        "are not of the last whole picture",
        || check_lines(&across),
    );
}

fn check_counted(run: &Play) {
    assert_eq!(
        run.uncounted, 0,
        "{} samples of the play have no interval steps",
        run.uncounted
    );
}

/// Every sample of every picture of the play has its interval steps, checkered or whole. Control: a source that keeps no
/// march, whose pictures count none.
#[test]
fn checkerboard_in_play_every_texel_has_its_interval_steps() {
    check_counted(&plays().permanent);
    check_counted(&plays().off);
    let none = play_on(
        Threaded::with_workers(Arc::new(Recording::default()), 1),
        Checkerboard::Permanent,
        CheckerControls::default(),
        false,
    );
    rejects_with("no march kept", "have no interval steps", || {
        check_counted(&none)
    });
}

/// The three states in play, the camera still. Control: the side that reads every setting as Permanent.
#[test]
fn checkerboard_in_play_the_three_states() {
    let runs = plays();
    check_states(&runs.permanent, &runs.motion_only, &runs.off);
    let ignored = CheckerControls {
        ignores_setting: true,
        ..Default::default()
    };
    let motion_only = play(Checkerboard::MotionOnly, ignored, false);
    rejects_with("the setting ignored", "Motion only checkered", || {
        check_states(&runs.permanent, &motion_only, &runs.off)
    });
}

/// At rest the figure is the full frame's, Off's, pixel for pixel. Control: the side that never asks for the fill-in.
#[test]
fn checkerboard_at_rest_the_figure_is_the_full_frames() {
    let runs = plays();
    check_rest_equals_full(&runs.permanent, &runs.off);
    let unfilled = play(
        Checkerboard::Permanent,
        CheckerControls {
            no_fill_in: true,
            ..Default::default()
        },
        false,
    );
    rejects_with("no fill-in", "pixels of the figure at rest differ", || {
        check_rest_equals_full(&unfilled, &runs.off)
    });
}

/// The app playing on the real side, Permanent, at a twentieth of speed 1 from 2 (a landing in 2.5 s, which a job
/// outlasts on no runner); once a frame presents a picture a landing behind,
/// an export is asked for. The presented picture's lag, and whether it is at the playhead, on the frame the export's
/// job is taken.
fn export_in_play(controls: CheckerControls) -> (Option<u32>, bool) {
    let (sim, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = RealSide::with_canvas(sim, render, canvas)
        .following(Threaded::with_workers(Arc::new(Cpu), 4));
    side.checker_controls = controls;
    let mut app = App::new(side, FORMAT);
    app.windows.run.quality.set_n(N);
    app.windows.run.refine = false;
    app.windows.run.gpu = false;
    app.windows.run.stand_in = false;
    let mut h = headless();
    app.set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(8.0))),
        no_history: false,
    });
    app.set_field(playhead_edit(2.0));
    frame_texts(&mut h, &mut app);
    let end = Instant::now() + Duration::from_secs(300);
    while app.side().computing() || !app.side().at_playhead() {
        assert!(Instant::now() < end, "the view never settled at 2");
        frame_texts(&mut h, &mut app);
        std::thread::sleep(Duration::from_millis(2));
    }
    // Slow enough that a landing's jobs land before the next: at speed 1 a loaded runner's playhead outruns every job,
    // each cancelled before it lands, and no picture a landing behind is ever presented.
    app.view.transport.speed = 0.05;
    app.view.transport.playing = true;
    let mut lags = Vec::new();
    while app.side().lag() != Some(1) {
        assert!(
            Instant::now() < end,
            "no frame in play presented a checkered picture: {lags:?}"
        );
        frame_texts(&mut h, &mut app);
        lags.push(app.side().lag());
        std::thread::sleep(Duration::from_millis(2));
    }
    let dir = crate::tests::scratch_path::unique(None, "principia-checker-export");
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    let path = dir.join("export.png");
    let _ = app.act_export(crate::windows::export::Act::SavePng {
        path,
        multiple: 1,
        pxpack: false,
        wgsl: false,
    });
    loop {
        assert!(Instant::now() < end, "the export was never taken");
        frame_texts(&mut h, &mut app);
        if app.png.lock().is_ok_and(|slot| slot.job.is_some()) {
            return (app.side().lag(), app.side().at_playhead());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn check_export_whole((lag, at_playhead): (Option<u32>, bool)) {
    assert_eq!(
        lag,
        Some(0),
        "the export took a picture with a texel a landing behind"
    );
    assert!(at_playhead, "the export took a picture not at the playhead");
}

/// An export asked for in play takes a picture with no texel a landing behind, at the playhead. Control: the side
/// whose export neither turns the checkerboard off nor waits.
#[test]
fn checkerboard_an_export_in_play_is_whole() {
    check_export_whole(export_in_play(CheckerControls::default()));
    rejects_with("the export not waiting", "a texel a landing behind", || {
        check_export_whole(export_in_play(CheckerControls {
            ignores_export: true,
            ..Default::default()
        }))
    });
}

/// The app playing, its figure failed (a horizon past the cap), an export asked for: how far the playhead moved over
/// the frames that follow. `shown_on_failure` the control's.
fn played_under_a_failed_export(shown_on_failure: bool) -> f64 {
    let (sim, render) = start();
    let side = RealSide::new(sim, render).following(crate::real::paced::Paced::new());
    let mut app = App::new(side, FORMAT);
    app.shown_on_failure = shown_on_failure;
    let mut h = headless();
    app.set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(300.0))),
        no_history: false,
    });
    app.set_field(playhead_edit(2.0));
    for _ in 0..4 {
        frame_texts(&mut h, &mut app);
    }
    assert!(app.side().failure().is_some(), "the figure did not fail");
    let dir = crate::tests::scratch_path::unique(None, "principia-failed-export");
    std::fs::create_dir_all(&dir).expect("a scratch dir");
    let _ = app.act_export(crate::windows::export::Act::SavePng {
        path: dir.join("export.png"),
        multiple: 1,
        pxpack: false,
        wgsl: false,
    });
    app.view.transport.playing = true;
    let from = app.snapshot().render.playhead.t;
    for _ in 0..20 {
        frame_texts(&mut h, &mut app);
        std::thread::sleep(Duration::from_millis(10));
    }
    app.snapshot().render.playhead.t - from
}

fn check_plays_on(moved: f64) {
    assert!(
        moved > 0.0,
        "playback stood still under an export its failed figure cannot take"
    );
}

/// A figure that failed holds no playback for an export it cannot take. Control: the figure counted as shown before
/// its failure is checked.
#[test]
fn an_export_waiting_on_a_failed_figure_holds_no_playback() {
    check_plays_on(played_under_a_failed_export(false));
    rejects_with(
        "the figure shown on failure",
        "playback stood still",
        || check_plays_on(played_under_a_failed_export(true)),
    );
}

fn check_one_landing_a_turn(run: &Play) {
    assert!(run.checkered > 0, "the play asked for no checkered job");
    assert_eq!(
        run.max_step, 1,
        "a texel went on {} landings in one job of the play",
        run.max_step
    );
}

/// In play under Permanent each texel marches one landing at a time: a landing takes two frames, half its texels
/// each. Control: the playhead's landing asked checkered on every frame it advances.
#[test]
fn checkerboard_in_play_a_texel_marches_one_landing_a_turn() {
    check_one_landing_a_turn(&plays().permanent);
    let every = play(
        Checkerboard::Permanent,
        CheckerControls {
            every_landing: true,
            ..Default::default()
        },
        false,
    );
    rejects_with("every landing checkered", "landings in one job", || {
        check_one_landing_a_turn(&every)
    });
}

/// The browser's march plays in halves as the worker threads' does, and comes to rest whole. Control: a play that
/// checkers nothing.
#[test]
fn checkerboard_on_the_page_plays_in_halves_and_rests_whole() {
    let mut page = Paced::new();
    // Many shares a frame: at the page's own 10 ms an unoptimised march takes thousands of frames.
    page.set_frame_budget(Some(Duration::from_millis(100)));
    let controls = CheckerControls::default();
    let run = play_on(page, Checkerboard::Permanent, controls, false);
    let off = play(Checkerboard::Off, controls, false);
    check_one_landing_a_turn(&run);
    assert_eq!(run.from_zero_after_first, 0, "a march began again from 0");
    check_lag(&run);
    check_whole_at_3(&run);
    check_counted(&run);
    check_rest_equals_full(&run, &off);
    rejects_with("a play that checkers nothing", "no checkered job", || {
        check_one_landing_a_turn(&off)
    });
}

/// The side at rest at 2 under Permanent, on the CPU march; then the playhead jumps forward to 6, as a scrub or a slow
/// source leaves it, and stands. The landings the pictures presented stand at until one is whole at 6.
fn jump_ahead(controls: CheckerControls) -> Vec<u32> {
    let (sim, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = RealSide::with_canvas(sim, render, canvas)
        .following(Threaded::with_workers(Arc::new(Cpu), 1));
    side.checker_controls = controls;
    side.set_quad_resolution(N);
    side.set_planner(planner_at(0.0, false));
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
    frames_until(&mut side, |s| !s.computing() && s.at_playhead());
    // Two frames a hair apart, so the next reads the playhead advancing.
    side.engine().set_field(playhead_edit(6.0));
    frame(&mut side);
    side.engine().set_field(playhead_edit(6.0 + 1e-9));
    let mut shown = Vec::new();
    let end = Instant::now() + Duration::from_secs(300);
    loop {
        assert!(Instant::now() < end, "the side never caught up to 6");
        frame(&mut side);
        if let Some(Some(k)) = side.drawn_landing() {
            if shown.last() != Some(&k) {
                shown.push(k);
            }
        }
        if side.drawn_landing() == Some(Some(landing(6))) && side.lag() == Some(0) {
            return shown;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn check_caught_up_whole(shown: &[u32]) {
    let between: Vec<u32> = shown
        .iter()
        .copied()
        .filter(|&k| k > landing(2) && k < landing(6))
        .collect();
    assert!(
        between.is_empty(),
        "the side stepped through the landings {between:?} on its way to a playhead ahead"
    );
}

/// A playhead more than a landing ahead of the step is caught up whole: no landing between is asked or presented.
/// Control: the side that steps to any playhead in halves.
#[test]
fn checkerboard_a_playhead_far_ahead_is_caught_up_whole() {
    check_caught_up_whole(&jump_ahead(CheckerControls::default()));
    rejects_with("steps in halves to any playhead", "stepped through", || {
        check_caught_up_whole(&jump_ahead(CheckerControls {
            no_catch_up: true,
            ..Default::default()
        }))
    });
}

fn check_halves(run: &Play) {
    assert!(
        run.flavours.iter().any(|&(_, c)| c),
        "the pan asked no checkered half: {:?}",
        run.flavours
    );
    // Read off the marches, not the asks: a whole half the view's own quads already in flight cover asks nothing.
    assert!(
        run.max_step <= 1,
        "a texel went on {} landings in one job of the pan",
        run.max_step
    );
    assert_eq!(
        run.from_zero_after_first, 0,
        "{} marches began from zero after the cover's first march",
        run.from_zero_after_first
    );
}

/// In a pan under Motion only, each landing is marched in two halves: a checkered half and then its whole one, the
/// cover's marches kept between them, so no texel goes on two landings in one job and no march after the cover's first
/// begins from zero. Controls: a cover quad held
/// in either flavour never asked again; a cover quad's march dropped once held.
#[test]
fn checkerboard_in_a_pan_each_landing_is_marched_in_halves() {
    check_halves(&play(
        Checkerboard::MotionOnly,
        CheckerControls::default(),
        true,
    ));
    rejects_with("the second half never asked", "landings in one job", || {
        check_halves(&play(
            Checkerboard::MotionOnly,
            CheckerControls {
                cover_any_flavour: true,
                ..Default::default()
            },
            true,
        ))
    });
    rejects_with("the cover's marches dropped", "began from zero", || {
        check_halves(&play(
            Checkerboard::MotionOnly,
            CheckerControls {
                drops_cover_marches: true,
                ..Default::default()
            },
            true,
        ))
    });
}

/// Motion only checkers a play the camera pans through, Off never does. Control: the side that reads the camera as
/// still.
#[test]
fn checkerboard_in_a_pan_motion_only_checkers() {
    let check = |motion_only: &Play, off: &Play| {
        assert!(
            motion_only.checkered > 0,
            "Motion only did not checker a play the camera pans through"
        );
        assert_eq!(off.checkered, 0, "Off checkered a pan");
    };
    let off = play(Checkerboard::Off, CheckerControls::default(), true);
    check(
        &play(Checkerboard::MotionOnly, CheckerControls::default(), true),
        &off,
    );
    let still = CheckerControls {
        still_camera: true,
        ..Default::default()
    };
    rejects_with(
        "the camera read as still",
        "Motion only did not checker",
        || check(&play(Checkerboard::MotionOnly, still, true), &off),
    );
}

/// A source that refuses copy 1's whole job at the first landing it was asked checkered at: a copy refused in the
/// fill-in.
struct RefusingFill {
    inner: Threaded,
    checkered_at: std::collections::HashSet<Option<u32>>,
    refuse: Option<engine::quadtree::planner::JobId>,
    refused: Arc<std::sync::atomic::AtomicBool>,
    /// Where set, every whole job at this landing fails: a fill-in that never comes.
    fail_whole_at: Arc<Mutex<Option<Option<u32>>>>,
    /// The landing of each whole job asked.
    whole_jobs: std::collections::HashMap<engine::quadtree::planner::JobId, Option<u32>>,
}

impl engine::quadtree::planner::QuadSource for RefusingFill {
    fn submit(
        &mut self,
        request: &engine::quadtree::planner::Request,
    ) -> engine::quadtree::planner::JobId {
        let key = &request.key;
        let job = self.inner.submit(request);
        if !key.checkered {
            self.whole_jobs.insert(job, key.landing);
        }
        if key.copy == 1 {
            if key.checkered {
                self.checkered_at.insert(key.landing);
            } else if self.refuse.is_none() && self.checkered_at.contains(&key.landing) {
                self.refuse = Some(job);
            }
        }
        job
    }

    fn poll(&mut self, budget: usize) -> Vec<engine::quadtree::planner::Delivery> {
        let mut out = self.inner.poll(budget);
        let fail_at = *self.fail_whole_at.lock().expect("the failing landing");
        for d in &mut out {
            if fail_at.is_some() && self.whole_jobs.get(&d.job).copied() == fail_at {
                d.result = Err("the fill-in failed".to_owned());
            }
            if Some(d.job) == self.refuse {
                d.result = Err("copy 1 refused".to_owned());
                self.refused.store(true, Ordering::SeqCst);
            }
        }
        out
    }

    fn cancel(&mut self, job: engine::quadtree::planner::JobId) {
        self.inner.cancel(job)
    }

    fn busy(&self) -> bool {
        self.inner.busy()
    }

    fn device(&self) -> engine::quadtree::device::Device {
        self.inner.device()
    }

    fn set_frame_budget(&mut self, budget: Option<Duration>) {
        self.inner.set_frame_budget(budget)
    }

    fn progress(&self) -> Option<(u64, u64)> {
        self.inner.progress()
    }

    fn keep(&mut self, wanted: &[engine::quadtree::cache::QuadKey]) {
        self.inner.keep(wanted)
    }

    fn marched(&mut self) -> engine::quadtree::planner::MarchCount {
        self.inner.marched()
    }

    fn checkers(&self) -> bool {
        self.inner.checkers()
    }
}

/// How a play is stopped in [`stopped_in_play`].
#[derive(Clone, Copy)]
enum Stop {
    /// Cancel pressed on a picture a landing behind.
    Cancel,
    /// Cancel pressed on a picture a landing behind, every whole job at its landing failing from then on.
    CancelFailing,
    /// The playhead stopped once copy 1's fill-in was refused, `E = 3`.
    Refused,
    /// `E = 3`: on a picture a landing behind, an export asked for and the view zoomed in a hair a frame for 200
    /// frames, revealing no new quad.
    Zoom,
}

/// The view settled at 2 under Permanent, played a landing at a time until `stop`, the playhead then left where it is
/// and an export asked for; the presented picture's lag once the side has nothing more to do, and whether the side
/// then calls the figure whole.
fn stopped_in_play(stop: Stop, controls: CheckerControls) -> (Option<u32>, bool) {
    let mut side = played_to(stop, controls);
    side.exporting(true);
    // The zoom: in a gesture no copy past 0 is asked. The side must not read the source idle (an export's release)
    // while a copy of the view's quads is not held whole: the lag reads copy 0 alone.
    let mut idle_behind = 0;
    if matches!(stop, Stop::Zoom) {
        for f in 1..=200u32 {
            side.set_planner(planner_at(f64::from(f) / 60.0, true));
            let z = f64::from(f) * 1e-4;
            side.show_span([z, z, 1.0 - z, 1.0 - z]);
            if !side.computing() && side.copies_not_whole > 0 {
                idle_behind += 1;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        for f in 201..=300u32 {
            side.set_planner(planner_at(f64::from(f) / 60.0, true));
            side.show_span([0.02, 0.02, 0.98, 0.98]);
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    assert_eq!(
        idle_behind, 0,
        "the side read idle on {idle_behind} frames of the zoom with a copy not held whole"
    );
    // A hang guard, not a measurement: four copies' fill-in on one worker takes minutes on a loaded runner.
    let rest = Instant::now() + Duration::from_secs(900);
    let mut idle = 0;
    while idle < 50 {
        assert!(Instant::now() < rest, "the side never came to rest");
        frame(&mut side);
        idle = if side.computing() { 0 } else { idle + 1 };
        std::thread::sleep(Duration::from_millis(2));
    }
    (side.lag(), side.whole())
}

/// The view settled at 2 under Permanent, played a landing at a time until `stop`: the side, the playhead left where it
/// stopped.
fn played_to(stop: Stop, controls: CheckerControls) -> RealSide {
    let (sim, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let refused = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fail_whole_at = Arc::new(Mutex::new(None));
    let source = RefusingFill {
        inner: Threaded::with_workers(Arc::new(Cpu), 1),
        checkered_at: Default::default(),
        refuse: None,
        refused: refused.clone(),
        fail_whole_at: fail_whole_at.clone(),
        whole_jobs: Default::default(),
    };
    let mut side = RealSide::with_canvas(sim, render, canvas).following(source);
    side.checker_controls = controls;
    side.set_quad_resolution(N);
    side.set_planner(planner_at(0.0, false));
    if matches!(stop, Stop::Refused | Stop::Zoom) {
        side.set_copies(3);
    }
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(8.0))),
        no_history: false,
    });
    let quality = side.engine().snapshot().sim.quality.clone();
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Quality(Quality {
            checkerboard: Checkerboard::Permanent,
            ..quality
        })),
        no_history: false,
    });
    side.engine().set_field(playhead_edit(2.0));
    let settled = |s: &RealSide| !s.computing() && s.at_playhead();
    frames_until(&mut side, settled);
    let end = Instant::now() + Duration::from_secs(300);
    'play: for k in landing(2) + 1..=landing(6) {
        let mut t = f64::from(k) / 8.0;
        loop {
            assert!(Instant::now() < end, "the play never stopped");
            side.engine().set_field(playhead_edit(t));
            frame(&mut side);
            match stop {
                Stop::Cancel if side.lag() == Some(1) => {
                    side.cancel_compute();
                    break 'play;
                }
                Stop::CancelFailing if side.lag() == Some(1) => {
                    *fail_whole_at.lock().expect("the failing landing") =
                        side.drawn_landing().flatten().map(Some);
                    side.cancel_compute();
                    break 'play;
                }
                Stop::Refused if refused.load(Ordering::SeqCst) => break 'play,
                Stop::Zoom if side.lag() == Some(1) => break 'play,
                _ => {}
            }
            if settled(&side) {
                break;
            }
            t += 1e-9;
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    side
}

fn check_stopped_whole((lag, whole): (Option<u32>, bool)) {
    assert_eq!(
        lag,
        Some(0),
        "the picture at rest has a texel a landing behind"
    );
    assert!(whole, "the side never calls the whole picture whole");
}

/// With `E = 3`, an export asked for on a picture a landing behind and the view zoomed in a hair: the side never reads
/// idle while a copy of the view's quads is not held whole, and at rest the picture is whole. Control: the count of quads still to do reading
/// copy 0 alone.
#[test]
fn checkerboard_an_export_in_a_zoom_waits_for_every_copy() {
    check_stopped_whole(stopped_in_play(Stop::Zoom, CheckerControls::default()));
    rejects_with("copy 0 counted alone", "read idle on", || {
        check_stopped_whole(stopped_in_play(
            Stop::Zoom,
            CheckerControls {
                counts_copy_zero_only: true,
                ..Default::default()
            },
        ))
    });
}

/// Cancel pressed on a picture a landing behind, its fill-in then failing: whether the side comes to rest and then
/// follows a scrub to landing 7, each within 3,000 frames.
fn cancelled_on_a_failing_fill(controls: CheckerControls) -> (bool, bool) {
    let mut side = played_to(Stop::CancelFailing, controls);
    let mut rested = false;
    for _ in 0..3000 {
        frame(&mut side);
        if !side.computing() {
            rested = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    side.engine().set_field(playhead_edit(7.0));
    let mut followed = false;
    for _ in 0..3000 {
        frame(&mut side);
        if side.drawn_landing() == Some(Some(landing(7))) {
            followed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    (rested, followed)
}

fn check_follows_after_a_failed_fill((rested, followed): (bool, bool)) {
    assert!(
        rested,
        "the side never came to rest after the fill-in failed"
    );
    assert!(followed, "the figure never followed the scrub");
}

/// Cancel pressed on a picture a landing behind, its fill-in's job then failing: the side halts, and the figure follows a
/// scrub. Control: the halt awaiting the failed fill-in.
#[test]
fn checkerboard_a_cancel_whose_fill_in_fails_halts() {
    check_follows_after_a_failed_fill(cancelled_on_a_failing_fill(CheckerControls::default()));
    rejects_with(
        "the halt awaiting the failed fill-in",
        "never came to rest",
        || {
            check_follows_after_a_failed_fill(cancelled_on_a_failing_fill(CheckerControls {
                finishes_through_failure: true,
                ..Default::default()
            }))
        },
    );
}

/// Cancel pressed on a picture a landing behind half its texels: the fill-in is finished, and the picture at rest, the
/// one an export takes, is whole. Control: the side that halts at once, the checkered picture standing.
#[test]
fn checkerboard_a_cancel_in_play_rests_whole() {
    check_stopped_whole(stopped_in_play(Stop::Cancel, CheckerControls::default()));
    rejects_with("Cancel halting at once", "a texel a landing behind", || {
        check_stopped_whole(stopped_in_play(
            Stop::Cancel,
            CheckerControls {
                halts_checkered: true,
                ..Default::default()
            },
        ))
    });
}

/// With `E = 3`, copy 1's fill-in refused: the refused copy is drawn as copy 0 and the picture at rest is whole.
/// Control: the refused copy's checkered body still counted among the bundle's flavours.
#[test]
fn checkerboard_a_copy_refused_in_the_fill_in_rests_whole() {
    check_stopped_whole(stopped_in_play(Stop::Refused, CheckerControls::default()));
    rejects_with(
        "the refused copy counted",
        "a texel a landing behind",
        || {
            check_stopped_whole(stopped_in_play(
                Stop::Refused,
                CheckerControls {
                    counts_refused_copies: true,
                    ..Default::default()
                },
            ))
        },
    );
}

fn check_kept(run: &Play) {
    assert!(
        run.moving.contains(&1),
        "the play presented no picture a landing behind"
    );
    assert!(run.kept > 0, "no texel's colour was kept in play");
    assert!(
        !run.in_play.is_empty() && run.in_play.len() == run.in_play_reshaded.len(),
        "the play never presented its last landing checkered"
    );
    let differ = run
        .in_play
        .chunks(4)
        .zip(run.in_play_reshaded.chunks(4))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        differ, 0,
        "{differ} pixels of the figure in play, its colours kept, differ from it with every texel behind shaded again"
    );
}

/// On the frame the play presents its last landing, a landing behind half the figure, the figure with its colours
/// kept is the same picture presented again with every texel behind shaded from its record, pixel for pixel.
/// Control: the side that keeps every colour, a fresh texel's too.
#[test]
fn checkerboard_in_play_a_kept_colour_is_the_texels_own() {
    check_kept(&plays().permanent);
    let stale = play(
        Checkerboard::Permanent,
        CheckerControls {
            keeps_every_colour: true,
            ..Default::default()
        },
        false,
    );
    rejects_with(
        "every colour kept",
        "differ from it with every texel",
        || check_kept(&stale),
    );
}

/// Two pictures of the same classes, each texel a landing behind, the second's read side at another landing, drawn one
/// after the other on a settled canvas; what its hold shades the texels behind under after the second.
fn behind_after_two(by_classes: bool) -> u32 {
    let (side, canvas) = super::real_copies::settled(0);
    canvas
        .hold_by_classes
        .store(by_classes, std::sync::atomic::Ordering::SeqCst);
    let base = canvas.current().1;
    let [w, h] = base.field.size;
    let picture = |serial: u64, horizon_steps: u32| crate::real::Payload {
        serial,
        hold: Some(Arc::new(crate::real::held::PictureHold {
            after: u64::MAX,
            classes: vec![engine::render::pipeline_cache::HOLD_BEHIND as u8; w * h],
            behind: engine::contract::stain::view::FrameInputs {
                horizon_steps,
                ..base.inputs
            },
            whole: None,
        })),
        ..(*base).clone()
    };
    let draw = || {
        let placement = Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        };
        let figure = side.figure(placement).expect("the canvas");
        crate::share::read_figure(
            figure.as_ref(),
            FORMAT,
            crate::share::Frame {
                window: [16, 12],
                clip: [0, 0, 16, 12],
            },
            1,
            [0, 0, 0, 255],
            &Default::default(),
        )
        .expect("the figure read back");
    };
    canvas.set_payload(picture(1_000, 3));
    draw();
    canvas.set_payload(picture(1_002, 5));
    draw();
    canvas
        .held_behind()
        .expect("a hold with texels behind")
        .horizon_steps
}

/// The second of two pictures of the same classes is shaded behind under its own landing's inputs. Control: the hold
/// set again only where its classes differ.
#[test]
fn checkerboard_a_new_picture_of_the_same_classes_is_shaded_behind_under_its_own_inputs() {
    let check = |by_classes| {
        let steps = behind_after_two(by_classes);
        assert_eq!(
            steps, 5,
            "the second picture's texels behind are shaded under horizon_steps {steps}, not its own 5"
        );
    };
    check(false);
    rejects_with("the hold set by its classes alone", "not its own 5", || {
        check(true)
    });
}
