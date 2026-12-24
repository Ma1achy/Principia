//! The precision events on the real engine: the snapshot's against the quads the settled view is drawn from, and the
//! label in the Navigate panel. The snapshot's quads are the stand-in's; the label's side is held at its first, so it is
//! read with nothing yet marched.

use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Plane, SimConfig};
use engine::contract::snapshot::Precision;
use engine::deep::{floor, switchover, Patched};
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Stored};
use engine::quadtree::adaptive::Decision;
use engine::quadtree::march::Threaded;
use engine::quadtree::Quad;

use super::support::{frame_texts, rejects_with};
use crate::app::App;
use crate::capture::{FORMAT, PIXELS_PER_POINT, SIZE};
use crate::explore::manifold_view::depth::{F32_FLOOR, NO_WARNING};
use crate::headless::Headless;
use crate::layout::Placement;
use crate::real::{capture_view, RealCanvas};
use crate::side::{EngineSide, FigureView, PlannerControls, RealSide};

/// The point zoomed on: no coordinate of its start is near 0.
const AT: [f64; 2] = [0.37, 0.61];

/// The CPU with every march waiting to be cancelled: a view none of whose quads has landed.
struct Waiting;

impl FieldBackend for Waiting {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        Cpu.stored(sim, size)
    }

    fn stored_until(
        &self,
        _: &SimConfig,
        _: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        while !cancel.is_set() {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(None)
    }
}

/// A side on `z_α × z_β`, no tilt and no slice offset, over a figure 64 pixels across of quads of 16 texels.
fn side() -> RealSide {
    let (sim, render) = capture_view();
    let blank = Field {
        size: [2, 2],
        outcomes: vec![Default::default(); 4],
    };
    let canvas = Arc::new(RealCanvas::open(&blank).expect("a GPU adapter for the real canvas"));
    let mut side = RealSide::with_canvas(sim, render, canvas);
    side.set_quad_resolution(16);
    side.set_copies(0);
    side.figure_view(FigureView {
        size: [64; 2],
        placement: Placement {
            centre: [0.0; 2],
            half: [0.5; 2],
        },
        clip: [0, 0, 64, 64],
        background: [0; 3],
    });
    side
}

/// The edits that put the view `zoom` octaves into `home` about [`AT`]; at 0, home itself.
fn zoomed(home: &Plane, zoom: f64) -> [SetField; 2] {
    let [a, b] = if zoom == 0.0 {
        [0.0; 2]
    } else {
        AT.map(|x| 2.0 * x - 1.0)
    };
    let s = libm::exp2(-zoom);
    [
        SimField::Z0(core::array::from_fn(|k| {
            home.z0[k] + a * home.q1[k] + b * home.q2[k]
        })),
        SimField::Basis {
            q1: home.q1.map(|x| s * x),
            q2: home.q2.map(|x| s * x),
        },
    ]
    .map(|edit| SetField {
        edit: Edit::Sim(edit),
        no_history: true,
    })
}

/// Frames until the view at `time` has every quad it asks for.
fn settle(side: &mut RealSide, time: f64) {
    let begun = Instant::now();
    for k in 0.. {
        side.set_planner(PlannerControls {
            foveation: false,
            focus_weight: 1.0,
            stand_in: true,
            gpu: false,
            time: time + f64::from(k),
            motion: true,
            refine: true,
            max_rel_depth: 8,
            frame_budget_ms: None,
        });
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        if k > 2 && !side.computing() && side.refinement().is_some_and(|r| r.settled()) {
            return;
        }
        assert!(begun.elapsed() < Duration::from_secs(60), "never settled");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The events as the quads the view is drawn from have them, read off the tree's own leaves.
fn drawn(side: &RealSide) -> Precision {
    let (anchor, n, tree) = side.planned().expect("a tree");
    let seen: Vec<_> = tree.leaves.iter().filter(|l| l.seen).collect();
    let sim = |address| Quad { address, n }.sim(&anchor);
    Precision {
        decode_switchover: seen.iter().any(|l| {
            let sim = sim(l.from);
            switchover::is_deep(&sim) && Patched::of(&sim).is_ok()
        }),
        at_f32_floor: seen
            .iter()
            .any(|l| l.decision == Decision::F32Floor && !floor::flat(&sim(l.from))),
    }
}

/// Pass criterion, written before the run: zoomed in from 16.5 octaves to 24, by half an octave about each place, and
/// settled at each, the snapshot carries each event exactly where a drawn quad of the settled tree has it, on the zoom's first frame
/// already; both are met on the way; and home again carries neither. Control: the events of the view one step back.
fn check_drawn(zooms: &[f64], late: bool) {
    let mut side = side().standing_in();
    let home = side.engine().snapshot().sim.plane;
    settle(&mut side, 0.0);
    assert_eq!(side.engine().snapshot().precision, Precision::default());
    let mut last = Precision::default();
    for (step, &zoom) in (1..).zip(zooms) {
        for edit in zoomed(&home, zoom) {
            side.engine().set_field(edit);
        }
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        let first = side.engine().snapshot().precision;
        settle(&mut side, 100.0 * f64::from(step));
        let settled = side.engine().snapshot().precision;
        assert_eq!(first, settled, "{zoom}: the event waited for the quads");
        let told = if late { last } else { settled.clone() };
        let drawn = drawn(&side);
        println!("{zoom}: {drawn:?}");
        assert_eq!(told, drawn, "{zoom}: not what the quads drawn have");
        last = settled;
    }
    assert!(last.decode_switchover && last.at_f32_floor, "{last:?}");
    for edit in zoomed(&home, 0.0) {
        side.engine().set_field(edit);
    }
    settle(&mut side, 1e4);
    assert_eq!(side.engine().snapshot().precision, Precision::default());
}

#[test]
fn the_snapshot_carries_the_events_of_the_quads_drawn() {
    check_drawn(&[16.5, 17.0, 17.5, 22.0, 22.5, 24.0], false);
    rejects_with(
        "the events a step late",
        "not what the quads drawn have",
        || check_drawn(&[17.0, 17.5], true),
    );
}

/// Pass criterion, written before the run: on the second frame of a zoom, with no other input, the Navigate panel reads
/// one label: "no warning" at home, the digits left past the switchover, "f32 floor" past the floor, and "no warning"
/// home again. Control: a side that tells the app of no crossing, whose label is the last view's.
fn check_label(side: RealSide) {
    let mut app = App::new(side, FORMAT);
    app.windows.run.quality.set_n(64);
    let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
    // Under the interval the app reads a snapshot at, so only a crossing told can show here.
    h.set_frame_step(1.0 / 60.0);
    let home = app.snapshot().sim.plane.clone();
    for (zoom, want) in [
        (0.0, NO_WARNING),
        (19.0, "f64 · 10 digits left"),
        (24.0, F32_FLOOR),
        (0.0, NO_WARNING),
        (24.0, F32_FLOOR),
        (0.0, NO_WARNING),
    ] {
        for edit in zoomed(&home, zoom) {
            app.set_field(edit);
        }
        let mut read = Vec::new();
        for _ in 0..2 {
            read = frame_texts(&mut h, &mut app);
        }
        let labels: Vec<&String> = read
            .iter()
            .filter(|t| *t == NO_WARNING || t.contains("f32 floor") || t.contains("digits left"))
            .collect();
        assert_eq!(
            labels,
            [want],
            "{zoom} octaves in: the label is another view's"
        );
    }
}

#[test]
fn the_label_follows_the_view_with_no_other_input() {
    check_label(side().following(Threaded::new(Arc::new(Waiting))));
    rejects_with(
        "a side that tells of no crossing",
        "the label is another view's",
        || {
            let side = side().following(Threaded::new(Arc::new(Waiting)));
            check_label(side.telling_no_crossing())
        },
    );
}
