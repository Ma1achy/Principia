//! The real field in the browser build: what the page opens on is the real engine's field, computed a share a frame and
//! drawn as each pass finishes. Each check also runs on an input it must reject (through `rejects`).
//!
//! The pass criteria, written before the runs:
//! - **the page's engine is the real one**: [`Start`]'s first picture, at the 64 × 64 the app shows, has at its 8 × 8
//!   lattice the outcomes `engine::field::Cpu` computes there (stored below from the desktop's own 64 × 64 field,
//!   `(state, detail)`, every one equal), the side it opens is not the mock, and the mock's field at the same samples
//!   is not those outcomes;
//! - **progress ends on the CPU's field**: at 16 × 16, the passes end after 4, 16, 64 and 256 samples, the last
//!   picture's outcomes and records equal `Cpu`'s `stored` for every sample (bit for bit: the same march), and after
//!   pass `k` every cell holds the sample at its lattice's corner at or before it;
//! - **the canvas takes a new picture in place**: after `set_payload` a plain draw is the draw of a canvas made on
//!   the new payload, differs from the draw before, and no pipeline was compiled for it;
//! - **frames drive it**: a side given a march keeps asking for frames until the march is done, then stops, and its
//!   canvas ends on the CPU's field.

use std::sync::OnceLock;

use engine::contract::interface::EngineInterface;
use engine::field::{Cpu, Field, FieldBackend, Outcome, Stored};

use super::real_stain_drawn::plain_in;
use super::support::rejects;
use crate::layout::Placement;
use crate::mock::field::MockField;
use crate::real::web::Start;
use crate::real::{capture_view, start, Payload, RealCanvas, FIELD_SIZE};
use crate::side::{EngineSide, FigureView, MockSide, RealSide};
use engine::quadtree::march::{strides, Progress};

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

/// Asserts that `field`'s outcomes at the 8 × 8 lattice are [`LATTICE`]'s.
fn check_lattice(field: &Field) {
    for (j, row) in LATTICE.iter().enumerate() {
        for (i, &(state, detail)) in row.iter().enumerate() {
            assert_eq!(
                field.at(8 * i, 8 * j),
                Outcome { state, detail },
                "the sample ({}, {}) is not the desktop's",
                8 * i,
                8 * j
            );
        }
    }
}

/// The first picture of the page's start, and its opened side, computed once.
fn started() -> &'static Start {
    static START: OnceLock<Start> = OnceLock::new();
    START.get_or_init(|| Start::new().expect("the page's start"))
}

#[test]
fn the_page_opens_on_the_desktops_field() {
    let first = started().first();
    assert_eq!(first.field.size, FIELD_SIZE);
    check_lattice(&first.field);
    let (sim, render) = capture_view();
    assert!(
        !RealSide::new(sim.clone(), render).is_mock(),
        "the page's side is the mock"
    );
    // The controls: the mock's field at the same samples, and the mock's side.
    let mock = MockField.field(&sim, FIELD_SIZE).expect("the mock's field");
    rejects("the mock's field", || check_lattice(&mock));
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

/// Every pass's picture of a 16 × 16 march, and how many samples each took, computed once.
fn passes() -> &'static Vec<(usize, Stored)> {
    static PASSES: OnceLock<Vec<(usize, Stored)>> = OnceLock::new();
    PASSES.get_or_init(|| {
        let (sim, _) = capture_view();
        let mut progress = Progress::new(&sim, [16, 16]).expect("the march");
        let mut out = Vec::new();
        // A step of one sample, so a pass's end is the only reason a step returns a picture.
        while !progress.finished() {
            if let Some(picture) = progress.step(1).expect("a step") {
                out.push((progress.computed(), picture.stored));
            }
        }
        out
    })
}

/// Asserts that `passes` end after 4, 16, 64 and 256 samples, the last the CPU's field and each earlier one its
/// lattice's.
fn check_passes(passes: &[(usize, Stored)], cpu: &Stored) {
    let ends: Vec<usize> = passes.iter().map(|p| p.0).collect();
    assert_eq!(
        ends,
        [4, 16, 64, 256],
        "the passes do not end where a lattice does"
    );
    let last = &passes[strides().len() - 1].1;
    assert_eq!(
        last.field, cpu.field,
        "the last picture's outcomes are not the CPU's"
    );
    assert!(
        last.records == cpu.records,
        "the last picture's records are not the CPU's"
    );
    for (k, (_, picture)) in passes.iter().enumerate() {
        let s = strides()[k];
        for y in 0..16 {
            for x in 0..16 {
                let corner = y / s * s * 16 + x / s * s;
                assert!(
                    picture.records[y * 16 + x] == cpu.records[corner],
                    "after pass {k} the cell ({x}, {y}) is not its lattice corner's sample"
                );
            }
        }
    }
}

#[test]
fn progress_ends_on_the_cpus_field() {
    check_passes(passes(), cpu16());
    // The controls: a last picture with its rows flipped, and a coarse picture one cell off its corner.
    let mut flipped = passes().clone();
    flipped[3].1.field.outcomes.reverse();
    rejects("a flipped last picture", || check_passes(&flipped, cpu16()));
    let mut shifted = passes().clone();
    shifted[0].1.records.rotate_left(1);
    rejects("a coarse picture off its corner", || {
        check_passes(&shifted, cpu16())
    });
}

/// A plain draw of `canvas`'s field, in the outcome stain.
fn drawn(canvas: &RealCanvas, size: [usize; 2]) -> Vec<u8> {
    plain_in(canvas, size, start().1.stain_graph)
}

#[test]
fn the_canvas_takes_a_new_picture_in_place() {
    let [coarse, fine] = [&passes()[0].1, &passes()[3].1];
    let (mut a, mut b) = (coarse.clone(), fine.clone());
    a.field.size = [16, 16];
    b.field.size = [16, 16];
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
    let start = Start::at([16, 16]).expect("the page's start");
    let context = crate::mock::canvas::open("web real field test").expect("a GPU adapter");
    let (mut side, canvas) = start.open(context);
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
    rejects("the first picture", || {
        check(&passes()[0].1.field);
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
