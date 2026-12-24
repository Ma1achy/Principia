//! The real field in the browser build: what the page opens on is the real engine's field, computed a share a frame. Each
//! check also runs on an input it must reject (through `rejects`).
//!
//! The pass criteria, written before the runs:
//! - **the page's engine is the real one**: the page's paced march of the capture view, at the 64 × 64 the app shows, has
//!   at its 8 × 8 lattice the outcomes `engine::field::Cpu` computes there (stored below from the desktop's own 64 × 64
//!   field, `(state, detail)`, every one equal), the side it opens is not the mock, and the mock's field at the same
//!   samples is not those outcomes;
//! - **the canvas takes a new picture in place**: after `set_payload` a plain draw is the draw of a canvas made on
//!   the new payload, differs from the draw before, and no pipeline was compiled for it;
//! - **frames drive it**: a side given a march keeps asking for frames until the march is done, then stops, and its
//!   canvas ends on the CPU's field.

use std::sync::OnceLock;

use engine::contract::interface::EngineInterface;
use engine::contract::sim_config::SimConfig;
use engine::field::{Cancel, Cpu, Field, FieldBackend, Outcome, Stored};
use engine::quadtree::cache::{QuadKey, Source};
use engine::quadtree::planner::{QuadSource, Request};
use engine::quadtree::Quad;

use super::real_stain_drawn::plain_in;
use super::support::rejects;
use crate::layout::Placement;
use crate::mock::field::MockField;
use crate::real::paced::Paced;
use crate::real::web::Start;
use crate::real::{capture_view, start, Payload, RealCanvas, FIELD_SIZE};
use crate::side::{EngineSide, FigureView, MockSide, RealSide};

/// The desktop's 64 × 64 field of the capture view, `(state, detail)` at every 8th sample across and up (rows from the
/// bottom).
const LATTICE: [[(u32, u32); 8]; 8] = [
    [
        (2, 0),
        (2, 0),
        (2, 0),
        (2, 0),
        (1, 0),
        (2, 2),
        (2, 2),
        (1, 0),
    ],
    [
        (2, 0),
        (2, 0),
        (2, 0),
        (2, 0),
        (1, 0),
        (0, 2),
        (2, 2),
        (2, 2),
    ],
    [
        (2, 0),
        (1, 0),
        (2, 0),
        (2, 0),
        (2, 0),
        (1, 0),
        (1, 0),
        (2, 2),
    ],
    [
        (0, 0),
        (2, 1),
        (2, 0),
        (2, 0),
        (1, 0),
        (1, 0),
        (2, 2),
        (2, 2),
    ],
    [
        (0, 1),
        (0, 1),
        (1, 0),
        (0, 1),
        (0, 2),
        (2, 2),
        (2, 2),
        (2, 2),
    ],
    [
        (2, 0),
        (1, 0),
        (2, 1),
        (2, 1),
        (0, 2),
        (0, 2),
        (2, 2),
        (2, 2),
    ],
    [
        (1, 0),
        (2, 2),
        (2, 1),
        (2, 1),
        (2, 1),
        (1, 0),
        (1, 0),
        (2, 2),
    ],
    [
        (2, 1),
        (2, 1),
        (2, 1),
        (2, 1),
        (1, 0),
        (1, 0),
        (2, 2),
        (2, 1),
    ],
];

/// Asserts that `field`'s outcomes, every `step`-th across and up, are [`LATTICE`]'s.
fn check_lattice(field: &Field, step: usize) {
    for (j, row) in LATTICE.iter().enumerate() {
        for (i, &(state, detail)) in row.iter().enumerate() {
            assert_eq!(
                field.at(step * i, step * j),
                Outcome { state, detail },
                "the sample ({}, {}) is not the desktop's",
                8 * i,
                8 * j
            );
        }
    }
}

/// The page's source's field of the 8 × 8 lattice of `sim`'s [`FIELD_SIZE`] samples: the view moved so that an 8 × 8
/// quad's samples are every 8th of the 64 × 64's, a move by 7/64 of the half width that no rounding touches.
fn paced_lattice(mut sim: SimConfig) -> Field {
    assert_eq!(FIELD_SIZE, [64, 64]);
    let window = &mut sim.chart.window;
    for (centre, half) in window.centre.iter_mut().zip(window.half) {
        *centre -= half * 7.0 / 64.0;
    }
    paced_field(sim)
}

/// The page's source's 8 × 8 field of `sim`.
fn paced_field(sim: SimConfig) -> Field {
    let quad = Quad::root(8);
    let mut source = Paced::new();
    source.submit(&Request {
        quad,
        key: QuadKey::from(&sim, &quad, Source::cpu()),
        // Not the quad's own, which is over the quad's window in place of the view's.
        sim,
        checker: None,
    });
    loop {
        if let Some(d) = source.poll(1).pop() {
            return d.result.expect("the capture view's march").field().clone();
        }
    }
}

#[test]
fn the_page_opens_on_the_desktops_field() {
    let (sim, render) = capture_view();
    check_lattice(&paced_lattice(sim.clone()), 1);
    assert!(
        !RealSide::new(sim.clone(), render).is_mock(),
        "the page's side is the mock"
    );
    // The controls: the mock's field at the same samples, and the mock's side.
    let mock = MockField.field(&sim, FIELD_SIZE).expect("the mock's field");
    rejects("the mock's field", || check_lattice(&mock, 8));
    rejects("the view not moved to the lattice", || {
        check_lattice(&paced_field(sim.clone()), 1)
    });
    rejects("the mock's side", || {
        let side = MockSide::new(crate::mock::MockEngine::new(), None);
        assert!(!side.is_mock(), "the page's side is the mock");
    });
}

/// The CPU's 16 × 16 field of the capture view, computed once.
fn cpu16() -> &'static Stored {
    static STORED: OnceLock<Stored> = OnceLock::new();
    STORED.get_or_init(|| {
        let (sim, _) = capture_view();
        Cpu.stored(&sim, [16, 16]).expect("the CPU's field")
    })
}

/// A plain draw of `canvas`'s field, in the outcome stain.
fn drawn(canvas: &RealCanvas, size: [usize; 2]) -> Vec<u8> {
    plain_in(canvas, size, start().1.stain_graph)
}

#[test]
fn the_canvas_takes_a_new_picture_in_place() {
    // The view's centre samples, then a supersampling copy's: another picture of one shape.
    let a = cpu16().clone();
    let b = Cpu
        .stored_copy_until(&capture_view().0, [16, 16], 1, &Cancel::new())
        .expect("the CPU's copy 1")
        .expect("a march nothing cancelled");
    let canvas = RealCanvas::of(Payload::stored(a)).expect("a GPU adapter");
    let before = drawn(&canvas, [16, 16]);
    let compiled = canvas.compiles();
    canvas.set_payload(Payload::stored(b.clone()));
    let after = drawn(&canvas, [16, 16]);
    let fresh = drawn(
        &RealCanvas::of(Payload::stored(b)).expect("a GPU adapter"),
        [16, 16],
    );
    let check = |after: &[u8], compiles: u64| {
        assert_ne!(before, after, "the new picture was not drawn");
        assert_eq!(after, fresh, "the picture is not the new payload's");
        assert_eq!(
            compiles, compiled,
            "a pipeline was compiled for the new picture"
        );
    };
    check(&after, canvas.compiles());
    // The controls: the old picture still drawn, and a canvas that compiled again.
    rejects("the old picture", || check(&before, compiled));
    rejects("a recompile", || check(&after, compiled + 1));
}

#[test]
fn frames_drive_the_march_to_the_cpus_field() {
    let context = crate::mock::canvas::open("web real field test").expect("a GPU adapter");
    let (mut side, canvas) = Start::opening().open(context);
    // The quad is asked for at 16 × 16 texels, whatever the figure's size in pixels.
    side.set_quad_resolution(16);
    side.figure_view(FigureView {
        size: [32, 32],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 32, 32],
        background: [0, 0, 0],
    });
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    assert!(side.computing(), "a march in progress asks for no frames");
    let mut frames = 0;
    while side.computing() {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        frames += 1;
        assert!(frames < 100_000, "the march never finishes");
    }
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    assert!(!side.is_mock());
    let _ = side.engine().snapshot();
    let check = |field: &Field| {
        assert_eq!(
            *field,
            cpu16().field,
            "the canvas does not end on the CPU's field"
        );
    };
    check(&canvas.drawn_field());
    rejects("the blank picture the page opens on", || {
        check(&crate::real::blank().field);
    });
}

/// Pass criterion, written before the run: the side the page runs (`web::page_side`) answers a CPU / GPU comparison's
/// request with `false`, so the Inspector and a pin start no worker thread on a build that has none. Control: the
/// desktop's side, which answers `true`.
fn check_page_compares_nothing(page: bool) {
    let (sim, render) = capture_view();
    let side = RealSide::new(sim.clone(), render);
    let mut side = if page {
        crate::real::web::page_side(side)
    } else {
        side
    };
    let key = engine::inspector::gpu_trace::TraceKey {
        sim,
        start: engine::inspector::gpu_trace::Start::Latent([0.1; 8]),
        marks: (
            engine::inspector::gpu_trace::FAITHFUL,
            engine::inspector::gpu_trace::PARTED,
        ),
    };
    assert!(!side.compare(key), "the page's side starts a comparison");
}

#[test]
fn web_page_side_runs_no_comparison() {
    check_page_compares_nothing(true);
}

#[test]
fn web_page_side_runs_no_comparison_control() {
    super::support::rejects_with("the desktop's side", "starts a comparison", || {
        check_page_compares_nothing(false)
    });
}
