//! The scrub on the real engine: the figure follows the playhead on the quadtree, and a scrub re-integrates. The side
//! follows the CPU march on one worker, 16 texels a quad, the start state's horizon 50, refining off, its view panned
//! by a quarter each way so it shows four quads, each its own job. The playhead is put at 40 and the view settled
//! there; then the playhead is scrubbed to 10, one `SetField`, and the frames run until the figure is at 10. Pass
//! criteria, written before the first run:
//!
//! - **`scrub_reintegrates`.** At 40 the figure stands at landing 320 (`40 / Δ_sync`, `Δ_sync = 1/8`). After the scrub
//!   the backend is entered once for each of the view's quads, every time at landing 80, each a march begun at `t = 0`
//!   ([`engine::field::Marcher::at_landing`]: there is no other way to a landing); the figure ends at landing 80; and
//!   every quad it draws holds, byte for byte, the records the CPU march of that quad stores at landing 80. No record
//!   of landing 320 is drawn at 10: the picture held at 40 is never read as the one at 10. While it re-integrates the
//!   progress is shown: some frame reads a fraction below 1. Control: a side keyed on the sim key alone, the playhead
//!   ignored, draws the horizon at 40 and fails.
//! - **`scrub_progress_real`.** The fraction read each frame (`EngineSide::refining`, landed quads over the view's
//!   quads) from the scrub's frame to the first frame the figure is drawn at the playhead: present on every such frame,
//!   never falling, below 1 on every frame before that first frame and exactly 1 on it. Controls: the recorded sequence
//!   with one fall put in, and with 100% read one frame before the figure reaches the playhead, each fail.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::SimConfig;
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Stored};
use engine::field_service::Body;
use engine::quadtree::march::Threaded;

use super::support::rejects;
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
}

/// What a run of the scrub came to.
struct Run {
    /// The landing the figure stood at before the scrub.
    before: Option<Option<u32>>,
    /// The landings the backend was entered for after the scrub.
    entered: Vec<Option<u32>>,
    /// Each frame from the scrub's to the one that settled.
    frames: Vec<Reading>,
    /// The quads the view shows, and what the figure draws of them at the end.
    quads: usize,
    drawn: Vec<(SimConfig, Body)>,
}

fn reading(side: &RealSide) -> Reading {
    Reading {
        fraction: side.refining(),
        at_playhead: side.at_playhead(),
        landing: side.drawn_landing(),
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

/// The scrub from 40 to 10 ([the module](self)) on a side `adapt` makes of the rig's.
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
    side.engine().set_field(playhead_edit(40.0));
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
    backend.landings.lock().expect("the record").clear();
    side.engine().set_field(playhead_edit(10.0));
    let frames = frames_until(&mut side, |s| !s.computing() && s.at_playhead());
    let entered = backend.landings.lock().expect("the record").clone();
    let drawn = side.drawn_bodies();
    let quads = side.refinement().map_or(0, |r| r.quads);
    Run {
        before,
        entered,
        frames,
        quads,
        drawn,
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
        Some(Some(landing(40))),
        "the figure did not stand at 40 before the scrub"
    );
    assert!(
        !run.entered.is_empty(),
        "the scrub began no march at landing {}",
        landing(10)
    );
    assert!(
        run.entered.iter().all(|l| *l == Some(landing(10))),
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
        Some(Some(landing(10))),
        "the figure did not end at 10"
    );
    assert_eq!(
        run.drawn.len(),
        run.quads,
        "a quad of the view is not drawn as its own"
    );
    for (sim, body) in &run.drawn {
        let own = Cpu
            .stored_at(sim, [N; 2], 0, Some(landing(10)), &Cancel::new())
            .expect("the quad's march")
            .expect("a march nothing cancelled");
        assert!(
            payload_bytes(body) == payload_bytes(&Body::Stored(own)),
            "a quad drawn at 10 is not the march's records at landing {}",
            landing(10)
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
